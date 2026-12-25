// Exercise the real client's notification sender with a disconnected target.
// Nothing here starts an SSH session or relies on a sampling interval.
import assert from 'node:assert/strict';
import {once} from 'node:events';
import {pathToFileURL} from 'node:url';
import {pluginPeer} from './plugin-peer.mjs';

const view = viewId => ({
  viewId, viewType:'overview',
  context:{workspaceId:viewId,serverId:'server',connectionId:'connection',generation:1}
});
const a = view('first'), b = view('second');
const read = (peer, owner, query = {action:'snapshot'}, observe = true) =>
  peer.request('ui.getView', {...owner,data:{read:query,observe}}).then(reply => reply.data);
const control = (peer, owner, action) =>
  peer.request('ui.event', {...owner,data:{action}}).then(reply => reply.data.revision);
const accepted = p => ({accepted:true, revision:p.revision});
async function within(promise, timeout = 3500) {
  let timer;
  try {
    return await Promise.race([promise, new Promise((_,reject) => {
      timer = setTimeout(() => reject(new Error('Timed out waiting for a view change or process exit')), timeout);
    })]);
  } finally { clearTimeout(timer); }
}

async function usingPeer(executable, changed, run) {
  const unexpected = [];
  const peer = pluginPeer(executable, (method,p) => {
    if (method === 'settings.get') return {values:{dynamicIntervalSeconds:'5'}};
    if (method === 'session.target.describe') return {
      context:p.expectedContext,state:'disconnected',closing:false,capabilities:[],target:null,targetSource:'unknown'
    };
    if (method === 'ui.changed') return changed(p);
    unexpected.push(method);
    throw new Error('Unexpected method ' + method);
  });
  try {
    await peer.initialize();
    await peer.request('ui.createView', a);
    await run(peer);
    assert.deepEqual(unexpected, []);
  } finally {
    if (peer.child.exitCode === null) await peer.kill();
  }
}

async function interleaving(executable) {
  const requests = Array.from({length:4}, () => Promise.withResolvers());
  const late = Promise.withResolvers(), retry = Promise.withResolvers();
  const received = [];
  await usingPeer(executable, async p => {
    const index = received.push(p) - 1;
    requests[index]?.resolve(p);
    if (index === 0) await late.promise;
    if (index === 2) await retry.promise;
    return accepted(p);
  }, async peer => {
    await peer.request('ui.createView', b);
    const first = await read(peer, a, undefined, false);
    assert.equal(first.changeRevision, first.revision);
    assert.equal((await read(peer, a, {action:'list',kind:'interfaces',expectedRevision:first.revision})).changeRevision, undefined);
    await assert.rejects(read(peer,a,{action:'snapshot',knownRevision:'01'}), {data:{code:'invalidParams'}});
    await control(peer,a,'pause');
    const snapshot = await read(peer,a,{action:'snapshot'},false);
    const observed = await read(peer,a,{action:'snapshot',knownRevision:snapshot.revision});
    assert.equal(observed.unchanged, true);
    assert.equal(observed.changeRevision, snapshot.revision);
    await read(peer,b);
    const changedA = await control(peer,a,'resume');
    const sent = await within(requests[0].promise);
    assert.deepEqual(sent,{viewId:a.viewId,expectedContext:a.context,revision:changedA});

    // While the first receipt is lost, a different view can still read and
    // change. After the bounded attempt it precedes any retry of the first.
    const changedB = await control(peer,b,'pause');
    assert.deepEqual(await within(requests[1].promise),{viewId:b.viewId,expectedContext:b.context,revision:changedB});
    assert.deepEqual(await within(requests[2].promise), sent);
    late.resolve();
    await control(peer,b,'resume'); // no second notification without a root read
    await read(peer,a);
    await control(peer,a,'pause');
    const latest = await control(peer,a,'resume');
    retry.resolve();
    assert.deepEqual(await within(requests[3].promise),{...sent,revision:latest});
    await peer.close();
    assert.equal(received.length,4);
  });
}

async function endWithPendingReply(executable, end) {
  const pending = Promise.withResolvers();
  await usingPeer(executable, p => {
    pending.resolve(p);
    return new Promise(() => {}); // deliberately never return the core reply
  }, async peer => {
    await read(peer,a);
    await control(peer,a,'pause');
    await within(pending.promise);
    if (end === 'shutdown') {
      await within(peer.close());
    } else {
      const exit = once(peer.child,'close');
      peer.child.stdin.end(end === 'eof' ? '' : '{broken\n');
      const [code,signal] = await within(exit);
      assert.equal(signal,null);
      assert.equal(code === 0,end === 'eof');
    }
  });
}

export async function verifyViewChanges(executable) {
  await interleaving(executable);
  for (const end of ['shutdown','eof','malformed']) await endWithPendingReply(executable,end);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  assert(process.argv[2],'Provide the native system-status executable path');
  await verifyViewChanges(process.argv[2]);
  console.log('View changes passed with a lost reply, late acknowledgements, concurrent views, shutdown, EOF and malformed input.');
}
