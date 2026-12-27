import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { strict as assert } from 'node:assert';

const bytes = readFileSync(process.argv[2]);
const { instance: { exports: guest } } = await WebAssembly.instantiate(bytes, {});
assert.equal(guest.abi_version(), 1);
assert.equal(guest.init(0, 0), 0);
const hash = createHash('sha256');
for (let t = 0; t < 2000; ++t) {
    const input = new DataView(guest.memory.buffer, guest.input_ptr(), 32);
    input.setFloat32(20, 1 / 60, true);
    assert.equal(guest.tick(t), 0);
    hash.update(new Uint8Array(guest.memory.buffer, guest.output_ptr(), guest.output_len()));
}
const result = hash.digest('hex');
assert.equal(result, readFileSync(new URL('./wave.sha256', import.meta.url), 'utf8').trim());
console.log('V8', result);
