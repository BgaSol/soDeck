import assert from 'node:assert/strict';

// Exercise the browser's native selection; a Range can intersect an unpainted iframe.
export async function assertWorkbenchSelection(page, board, frame) {
  await page.evaluate(async()=>{
    await Promise.all(document.getAnimations().filter(a=>a.effect?.getComputedTiming().endTime!==Infinity).map(a=>a.finished.catch(()=>{})));
    await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)));
  });
  await board.locator('.component-tabs').first().focus();
  await page.evaluate(() => getSelection().removeAllRanges());
  const child=await (await frame.elementHandle()).contentFrame();
  if(await child.evaluate(()=>getComputedStyle(document.documentElement).getPropertyValue('--panel').trim())) {
    const panel=await page.evaluate(()=>getComputedStyle(document.documentElement).getPropertyValue('--panel').trim());
    await child.waitForFunction(panel=>getComputedStyle(document.documentElement).getPropertyValue('--panel').trim()===panel,panel);
  }
  // Sample a quiet corner: live plugin text/metrics can change between captures.
  const r=await frame.boundingBox(),clip={x:r.x+r.width-32,y:r.y+r.height-32,width:8,height:8};
  const capture=()=>page.screenshot({clip,animations:'disabled',caret:'hide'});
  const before = await capture();
  await page.keyboard.press(process.platform === 'darwin' ? 'Meta+A' : 'Control+A');
  const after = await capture();
  try { assert(after.equals(before), 'Host select-all must not paint a selection over the plugin iframe'); }
  finally { await page.evaluate(() => getSelection().removeAllRanges()); }
}
