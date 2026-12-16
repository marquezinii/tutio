// Fails a build whose app outgrew its budget: one of the product's promises is a small app.
//   node scripts/size-gate.mjs <file> <limit-in-MB>
import { statSync } from "node:fs";
import { basename } from "node:path";
import { fileURLToPath } from "node:url";

const human = (bytes) =>
  bytes >= 1 << 20 ? `${(bytes / (1 << 20)).toFixed(1)} MB` : `${(bytes / 1024).toFixed(1)} KB`;

/** Whether `file` fits in `limitBytes`, with a line saying both sizes. */
export function checkSize(file, limitBytes) {
  const size = statSync(file).size;
  const ok = size <= limitBytes;
  const message = ok
    ? `${basename(file)}: ${human(size)}, within the ${human(limitBytes)} limit`
    : `${basename(file)} is ${human(size)}, over the ${human(limitBytes)} limit`;
  return { ok, size, message };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [file, mb] = process.argv.slice(2);
  if (!file || !(Number(mb) > 0)) {
    console.error("usage: node scripts/size-gate.mjs <file> <limit-in-MB>");
    process.exit(2);
  }
  const result = checkSize(file, Number(mb) * (1 << 20));
  (result.ok ? console.log : console.error)(result.message);
  process.exit(result.ok ? 0 : 1);
}
