use super::*;

enum Reader {
    Local(tokio::fs::ReadDir),
    Remote {
        session: Arc<Sftp>,
        handle: SftpHandle,
    },
}
pub(super) struct Cursor {
    batch: String,
    context: Context,
    page: tokio::sync::Mutex<Page>,
}
struct Page {
    reader: Reader,
    pending: VecDeque<Value>,
    eof: bool,
    touched: Instant,
}
impl Drop for Page {
    fn drop(&mut self) {
        if let Reader::Remote { session, .. } = &self.reader {
            // Only this cursor owns the channel, including an interrupted READDIR.
            let _ = session.raw.close_session();
        }
    }
}
impl Page {
    async fn read(&mut self, core: &AppCore) -> Result<Value, OperationError> {
        self.touched = Instant::now();
        let mut entries = Vec::new();
        let mut bytes = 0;
        loop {
            if self.pending.is_empty() && !self.eof {
                match &mut self.reader {
                    Reader::Local(directory) => match directory.next_entry().await.map_err(err)? {
                        Some(entry) => {
                            let name = entry.file_name().into_string().map_err(|_| {
                                failure(
                                    "invalidName",
                                    localization::text(
                                        core.locale().language,
                                        "operation.filenameUtf8",
                                        &json!({}),
                                        "文件名无法用 UTF-8 表示",
                                    ),
                                )
                            })?;
                            let attrs = local_attrs(
                                &tokio::fs::symlink_metadata(entry.path())
                                    .await
                                    .map_err(err)?,
                            );
                            self.pending.push_back(json!({"name":name,"attrs":attrs}));
                        }
                        None => self.eof = true,
                    },
                    Reader::Remote { session, handle } => {
                        match session.raw.readdir(&*handle).await {
                            Ok(page) => {
                                for entry in page.files {
                                    if entry.filename != "." && entry.filename != ".." {
                                        self.pending.push_back(json!({"name":entry.filename,"attrs":remote_attrs(&entry.attrs)}));
                                    }
                                }
                            }
                            Err(e) if eof(&e) => self.eof = true,
                            Err(e) => return Err(err(e)),
                        }
                    }
                }
            }
            let Some(entry) = self.pending.front() else {
                if self.eof {
                    break;
                }
                continue;
            };
            let size = serde_json::to_vec(entry).map_err(err)?.len();
            if size > PAGE_BYTES {
                return Err(failure(
                    "invalidName",
                    localization::text(
                        core.locale().language,
                        "directory.entryTooLarge",
                        &json!({}),
                        "目录条目超过单页大小限制",
                    ),
                ));
            }
            if entries.len() >= 100 || bytes + size > PAGE_BYTES {
                break;
            }
            bytes += size;
            entries.push(self.pending.pop_front().unwrap());
        }
        Ok(json!({"entries":entries,"more":!self.eof || !self.pending.is_empty()}))
    }
}
impl Operations {
    fn register_cursor(
        &self,
        core: &AppCore,
        id: String,
        cursor: Cursor,
        cancel: &CancellationToken,
    ) -> Result<(), OperationError> {
        let cancelled = self.cancelled_batches.lock().unwrap();
        let batches = self.batches.lock().unwrap();
        if cancel.is_cancelled()
            || cancelled.contains(&cursor.batch)
            || batches.get(&cursor.batch) != Some(&cursor.context)
        {
            return Err(failure(
                "expired",
                localization::text(
                    core.locale().language,
                    "operation.batchExpired",
                    &json!({}),
                    "文件批次已结束或上下文改变",
                ),
            ));
        }
        let mut cursors = self.cursors.lock().unwrap();
        cursors.retain(|_, cursor| {
            cursor.page.try_lock().map_or(true, |page| {
                page.touched.elapsed() < Duration::from_secs(120)
            })
        });
        if cursors.len() >= 4 {
            return Err(failure(
                "busy",
                localization::text(
                    core.locale().language,
                    "directory.cursorLimit",
                    &json!({}),
                    "目录游标已满，请关闭已完成的遍历",
                ),
            ));
        }
        cursors.insert(id, Arc::new(cursor));
        Ok(())
    }
    pub(super) fn end_batch(&self, batch: &str) {
        let mut cancelled = self.cancelled_batches.lock().unwrap();
        let mut batches = self.batches.lock().unwrap();
        batches.remove(batch);
        self.cursors
            .lock()
            .unwrap()
            .retain(|_, cursor| cursor.batch != batch);
        cancelled.remove(batch);
    }
    pub(super) fn retire_cursor(&self, id: &str, batch: &str, context: &Context) {
        let mut cursors = self.cursors.lock().unwrap();
        if cursors
            .get(id)
            .is_some_and(|c| c.batch == batch && c.context == *context)
        {
            cursors.remove(id);
        }
    }
}
impl Io {
    pub(super) async fn open_cursor(&self, endpoint: Endpoint) -> Result<Value, OperationError> {
        if self
            .inspect(&endpoint)
            .await?
            .is_none_or(|a| a["kind"] != "directory")
        {
            return Err(failure(
                "invalid",
                localization::text(
                    self.core.locale().language,
                    "directory.notOrdinary",
                    &json!({}),
                    "此条目不是普通目录",
                ),
            ));
        }
        let reader = match endpoint {
            Endpoint::Local(path) => Reader::Local(tokio::fs::read_dir(path).await.map_err(err)?),
            Endpoint::Remote(path) => Reader::Remote {
                handle: self.session.raw.opendir(path).await.map_err(err)?.handle,
                session: self.session.clone(),
            },
        };
        let mut page = Page {
            reader,
            pending: VecDeque::new(),
            eof: false,
            touched: Instant::now(),
        };
        let mut result = page.read(&self.core).await?;
        if result["more"] == true {
            let id = self.core.next_id();
            let cursor = Cursor {
                batch: self.operation.request["batchId"].as_str().unwrap().into(),
                context: self.owner.context.clone(),
                page: tokio::sync::Mutex::new(page),
            };
            self.resource.operations.register_cursor(
                &self.core,
                id.clone(),
                cursor,
                &self.operation.cancel,
            )?;
            result["cursor"] = json!(id);
        }
        Ok(result)
    }
}
pub(super) async fn action(
    core: &AppCore,
    operations: &Operations,
    context: &Context,
    batch: &str,
    p: &Value,
) -> Result<Value, OperationError> {
    let id = string(p, "cursor")?;
    if p["kind"] == "closeCursor" {
        operations.retire_cursor(id, batch, context);
        return Ok(json!({}));
    }
    let cursor = operations
        .cursors
        .lock()
        .unwrap()
        .get(id)
        .cloned()
        .filter(|c| c.context == *context && c.batch == batch)
        .ok_or_else(|| {
            failure(
                "expired",
                localization::text(
                    core.locale().language,
                    "directory.operationCursorExpired",
                    &json!({}),
                    "目录游标已失效",
                ),
            )
        })?;
    let mut page = cursor.page.lock().await;
    if page.touched.elapsed() > Duration::from_secs(120) {
        operations.retire_cursor(id, batch, context);
        return Err(failure(
            "expired",
            localization::text(
                core.locale().language,
                "directory.reenumerate",
                &json!({}),
                "目录游标已失效，请重新枚举",
            ),
        ));
    }
    let result = page.read(core).await;
    let mut result = match result {
        Ok(result) => result,
        Err(error) => {
            operations.retire_cursor(id, batch, context);
            return Err(error);
        }
    };
    let cancelled = operations.cancelled_batches.lock().unwrap();
    let batches = operations.batches.lock().unwrap();
    let mut cursors = operations.cursors.lock().unwrap();
    if cancelled.contains(batch)
        || batches.get(batch) != Some(context)
        || !cursors
            .get(id)
            .is_some_and(|current| Arc::ptr_eq(current, &cursor))
    {
        cursors.remove(id);
        return Err(failure(
            "expired",
            localization::text(
                core.locale().language,
                "directory.batchEnded",
                &json!({}),
                "文件批次或目录游标已结束",
            ),
        ));
    }
    if result["more"] == true {
        result["cursor"] = json!(id);
    } else {
        cursors.remove(id);
    }
    Ok(result)
}

#[cfg(test)]
mod tests;
