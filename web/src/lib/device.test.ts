import assert from 'node:assert/strict';
import { it } from 'node:test';
import { describeDevice, lastSeen } from './device.ts';

const mac = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko)';
const windows = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko)';
const iphone = 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko)';

it('names the app and each browser apart', () => {
  for (const [userAgent, platform, app, want] of [
    [`${mac} Safari/605.1.15`, 'MacIntel', true, { platform: 'macos', name: 'Legos Studio on Mac' }],
    [`${mac} Chrome/143.0.0.0 Safari/537.36`, 'MacIntel', false, { platform: 'macos', name: 'Chrome on Mac' }],
    [`${mac} Version/18.0 Safari/605.1.15`, 'MacIntel', false, { platform: 'macos', name: 'Safari on Mac' }],
    ['Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:145.0) Gecko/20100101 Firefox/145.0', 'MacIntel', false, { platform: 'macos', name: 'Firefox on Mac' }],
    [`${windows} Chrome/143.0.0.0 Safari/537.36 Edg/143.0.0.0`, 'Win32', false, { platform: 'windows', name: 'Edge on Windows' }],
    [`${iphone} Version/18.0 Mobile/15E148 Safari/604.1`, 'iPhone', false, { platform: 'ios', name: 'Safari on iPhone' }],
    [`${iphone} CriOS/143.0.0.0 Mobile/15E148 Safari/604.1`, 'iPhone', false, { platform: 'ios', name: 'Chrome on iPhone' }],
    ['Mozilla/5.0 (Linux; Android 15) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Mobile Safari/537.36', 'Linux armv81', false, { platform: 'android', name: 'Chrome on Android' }],
    ['Mozilla/5.0 (X11; Linux x86_64; rv:145.0) Gecko/20100101 Firefox/145.0', 'Linux x86_64', false, { platform: 'cli', name: 'Firefox on Linux' }],
    ['something else', '', false, { platform: 'cli', name: 'Browser' }],
  ] as const) {
    assert.deepEqual(describeDevice(userAgent, platform, app), want, userAgent);
  }
});

it('says when a device was last seen', () => {
  assert.match(lastSeen({ last_seen_at: '2026-12-16T05:54:56.176Z' }), /^Last seen 1[56] Dec at \d\d:\d\d$/);
  assert.equal(lastSeen({ last_seen_at: null }), 'Never seen');
});
