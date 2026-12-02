use super::*;
impl Directory {
    pub(super) async fn close(&mut self, raw: &RawSftpSession) {
        if let Some(handle) = self.handle.take() {
            let _ = raw.close(handle).await;
        }
    }
}
impl AppCore {
    pub(super) async fn list_directory(
        &self,
        s: &mut State,
        p: &Value,
        context: &Context,
    ) -> Result<Value, String> {
        let mut cursor = p["cursor"].as_str().unwrap_or("").to_string();
        if p["next"] != true {
            let target = path(self.locale().language, &p)?.to_string();
            let old = s.directories.remove(&cursor);
            if let Some(mut old) = old {
                if let Some(f) = &s.session {
                    old.close(&f.raw).await;
                }
            }
            let f = sftp(self, s, context).await?;
            {
                let State {
                    directory_order,
                    directories,
                    ..
                } = &mut *s;
                directory_order.retain(|id| directories.contains_key(id));
                if s.directories.len() >= 32 {
                    if let Some(id) = s.directory_order.pop_front() {
                        if let Some(mut old) = s.directories.remove(&id) {
                            old.close(&f.raw).await;
                        }
                    }
                }
            }
            let resolved = canonical(self, &f.raw, &target).await?;
            let handle = f.raw.opendir(resolved.clone()).await.map_err(err)?.handle;
            let directory = Directory {
                path: resolved,
                handle: Some(handle),
                pending: VecDeque::new(),
            };
            cursor = self.next_id();
            s.directories.insert(cursor.clone(), directory);
            s.directory_order.push_back(cursor.clone());
        }
        let State {
            session,
            directories,
            ..
        } = &mut *s;
        let f = session.as_ref().ok_or(localization::text(
            self.locale().language,
            "directory.sessionExpired",
            &json!({}),
            "文件会话已失效，请刷新目录",
        ))?;
        if f.context != *context {
            return Err(localization::text(
                self.locale().language,
                "directory.connectionChanged",
                &json!({}),
                "连接已更换，请刷新目录",
            )
            .into());
        }
        let d = directories.get_mut(&cursor).ok_or(localization::text(
            self.locale().language,
            "directory.cursorExpired",
            &json!({}),
            "目录游标已失效，请刷新此目录",
        ))?;
        let mut entries = Vec::new();
        while entries.len() < 100 {
            if let Some(v) = d.pending.pop_front() {
                entries.push(v);
                continue;
            }
            let Some(handle) = &d.handle else { break };
            match f.raw.readdir(handle).await {
                Ok(batch) => {
                    for entry in batch.files {
                        if entry.filename != "." && entry.filename != ".." {
                            d.pending.push_back(
                                json!({"name":entry.filename,"attrs":attrs(&entry.attrs)}),
                            );
                        }
                    }
                }
                Err(e) if eof(&e) => {
                    d.close(&f.raw).await;
                }
                Err(e) => return Err(err(e)),
            }
        }
        let more = d.handle.is_some() || !d.pending.is_empty();
        let result = json!({"path":d.path,"entries":entries,"more":more,"cursor":if more {Some(cursor.as_str())}else{None}});
        if !more {
            directories.remove(&cursor);
        }
        Ok(result)
    }
}
