const test = require('node:test');
const assert = require('node:assert/strict');
const {
  filterEntries,
  paginate,
  formatTimestamp,
  statusLabel,
  statusClass,
  truncateMiddle,
} = require('./transaction-history.js');

const entries = [
  {
    action: 'grant_access',
    microContract: 'access_control',
    contractAddress: 'CAAA',
    status: 'success',
    timestamp: Date.UTC(2026, 9, 1, 12),
  },
  {
    action: 'verify_proof',
    microContract: 'zk_verifier',
    contractAddress: 'CBBB',
    status: 'error',
    timestamp: Date.UTC(2026, 9, 3, 8),
  },
  {
    action: 'add_record',
    microContract: 'vision_records',
    contractAddress: 'CCCC',
    status: 'pending',
    timestamp: Date.UTC(2026, 9, 5, 23),
  },
];

test('date filters keep only entries inside the inclusive UTC range (#579)', () => {
  // The regex used to be written as \\d inside a literal and never matched a date.
  const result = filterEntries(entries, { from: '2026-10-02', to: '2026-10-05' });
  assert.deepEqual(
    result.map((e) => e.action),
    ['add_record', 'verify_proof']
  );
});

test('search matches action, micro-contract or address, newest first', () => {
  assert.deepEqual(
    filterEntries(entries, { search: 'zk_' }).map((e) => e.action),
    ['verify_proof']
  );
  assert.deepEqual(
    filterEntries(entries, { search: 'cccc' }).map((e) => e.action),
    ['add_record']
  );
  assert.equal(filterEntries(entries, {})[0].action, 'add_record');
});

test('statusLabel and statusClass map known statuses and pass unknown ones through', () => {
  assert.equal(statusLabel('success'), 'Confirmed');
  assert.equal(statusLabel('ERROR'), 'Failed');
  assert.equal(statusLabel('pending'), 'Pending');
  assert.equal(statusLabel('queued'), 'queued');
  assert.equal(statusClass('success'), 'success');
  assert.equal(statusClass('queued'), 'default');
});

test('paginate clamps the page and formatTimestamp handles milliseconds', () => {
  const view = paginate([1, 2, 3], 9, 2);
  assert.deepEqual(view, { items: [3], page: 2, pageCount: 2, total: 3 });
  assert.equal(formatTimestamp(Date.UTC(2026, 9, 1, 12)), '2026-10-01 12:00:00 UTC');
  assert.equal(formatTimestamp('bad'), '-');
  assert.equal(truncateMiddle('GABCDEFGHIJKLMNOP'), 'GABCDE...KLMNOP');
});
