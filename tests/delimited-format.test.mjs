import assert from 'node:assert/strict';
import test from 'node:test';
import {detectDelimitedFormat, delimiterSampleLimit} from '../frontend/delimited-format.js';

test('table view detects the separator outside quoted and multiline fields', () => {
  assert.equal(detectDelimitedFormat('city,notes\r\nRome,"a\tb\r\nc"\r\nOslo,"say ""hi"""'), 'csv');
  assert.equal(detectDelimitedFormat('city\tnotes\rRome\t"a, b"\r\rOslo\t'), 'tsv');
});

test('table view asks for a delimiter when the sample cannot distinguish one', () => {
  for (const sample of ['', 'one, line', 'alpha\nbeta', 'a,b\tc\nx,y\tz', 'a,b,c\nx,y']) {
    assert.equal(detectDelimitedFormat(sample), null);
  }
});

test('format suggestion uses only complete records at the sample boundary', () => {
  const longField = 'x'.repeat(delimiterSampleLimit);
  assert.equal(detectDelimitedFormat('a,b\n1,2\n'+longField), 'csv');
  assert.equal(detectDelimitedFormat('a,b\n'+longField+',2'), null);
  assert.equal(detectDelimitedFormat('x,y\n'.repeat(8)+'another\tformat'), 'csv');
});
