import test from 'node:test';
import assert from 'node:assert/strict';
import {setImmediate} from 'node:timers/promises';
import {viewRefresh} from '../plugins/docker/ui/view-refresh.js';

test('Docker combines notifications during a slow read and compares u64 revisions exactly', async () => {
  const first = Promise.withResolvers();
  let calls = 0;
  const sync = viewRefresh(() => true, () => ++calls === 1 ? first.promise : '9007199254740993', assert.fail);
  const reading = sync.refresh();
  await setImmediate();
  sync.changed({revision:'9007199254740993'});
  sync.changed({revision:'9007199254740992'});
  assert.equal(calls, 1);
  first.resolve('9007199254740992');
  await reading;
  await sync.changed({revision:'9007199254740993'});
  assert.equal(calls, 2);
});

test('Docker discards old projections across hide, restore and remount', async () => {
  const old = Promise.withResolvers(), applied = [];
  let visible = true, calls = 0;
  const sync = viewRefresh(() => visible, async current => {
    const value = ++calls === 1 ? await old.promise : '1';
    if (current()) applied.push(value);
    return value;
  }, assert.fail);
  const reading = sync.refresh();
  await setImmediate();
  visible = false;
  sync.invalidate();
  await sync.changed({revision:'32'});
  assert.equal(calls, 1);
  sync.reset();
  visible = true;
  await sync.refresh();
  old.resolve('31');
  await reading;
  assert.deepEqual(applied, ['1']);
});

test('Docker limits failed reads and cancels scheduled retries when a view freezes', async t => {
  t.mock.timers.enable({apis:['setTimeout']});
  let calls = 0;
  const sync = viewRefresh(() => true, () => { calls++; throw Error('offline'); }, () => {});
  await sync.refresh();
  for (const delay of [250, 1000, 3000, 60000]) {
    t.mock.timers.tick(delay);
    await setImmediate();
  }
  assert.equal(calls, 4);
  sync.reset();
  await sync.refresh();
  sync.invalidate();
  t.mock.timers.tick(60000);
  await setImmediate();
  assert.equal(calls, 5);
});
