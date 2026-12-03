// The phone remote page's own scripts (noble, then Needle's protocol), run in Node against a
// real remote: see `the_page_script_talks_to_the_remote` in src/remote.rs.
// node remote_page.cjs <scripts.js> <address with #secret>
'use strict';
globalThis.self = globalThis;
const fs = require('fs');
const vm = require('vm');
const [script, link] = process.argv.slice(2);
vm.runInThisContext(fs.readFileSync(script, 'utf8'));

function check(ok, what) { if (!ok) throw new Error(what); }

(async () => {
  const [base, secret] = link.split('#');
  const remote = self.NeedleRemote.open(secret, base);
  check(remote, 'the page took its address');
  check(!self.NeedleRemote.open(secret.slice(0, -3) + 'AAA', base), 'another secret does not fit');
  check(!self.NeedleRemote.open('', base), 'no secret: no remote');
  const state = await remote.json({ op: 'state' });
  check(state.status === 200 && state.body.playing === false, 'state: ' + JSON.stringify(state));
  const found = await remote.json({ op: 'search', q: 'harbor' });
  check(found.body[0].title === 'Harbor Lights', 'search: ' + JSON.stringify(found));
  // Requests that overtake each other all count.
  const many = await Promise.all([1, 2, 3, 4, 5, 6].map(() => remote.json({ op: 'state' })));
  check(many.every(m => m.status === 200), 'several at once');
  const refused = await remote.json({ op: 'act', action: 'volume', body: { value: 7 } });
  check(refused.status === 400 && /volume|valid/i.test(JSON.stringify(refused.body)) || refused.status === 400, 'refused: ' + JSON.stringify(refused));
  const volume = await remote.json({ op: 'act', action: 'volume', body: { value: 0.25 } });
  check(volume.status === 200, 'volume: ' + JSON.stringify(volume));
  // A session the computer lost (it started again): the page says hello again by itself.
  (await remote.session()).id = 'lost';
  const again = await remote.json({ op: 'state' });
  check(again.status === 200, 'after a lost session');
  const missing = await remote.ask({ op: 'cover', id: 'none' });
  check(missing.head.status === 404, 'no cover');
  console.log('PAGE OK');
})().catch(error => { console.error(error); process.exit(1); });
