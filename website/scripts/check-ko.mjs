// Drift gate for the hand-translated Korean pages.
// Every page under src/content/docs/ko/docs/ is a translation of one English page in docs/.
// The page names its source (`translationOf`) and the first 12 hex digits of the SHA-256 of that
// source when it was translated (`sourceSha256`). A changed English source fails this check until
// the translation is reviewed and the pin is updated.
import { createHash } from 'node:crypto';
import { readdir, readFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const site = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const repo = path.resolve(site, '..');
const root = path.join(site, 'src/content/docs/ko/docs');

const pages = (await readdir(root, { recursive: true }))
	.map((rel) => rel.split(path.sep).join('/'))
	.filter((rel) => rel.endsWith('.mdx'));

const problems = [];
for (const rel of pages) {
	const text = await readFile(path.join(root, rel), 'utf8');
	const frontmatter = text.match(/^---\n([\s\S]*?)\n---/)?.[1] ?? '';
	const source = frontmatter.match(/^translationOf:\s*(\S+)\s*$/m)?.[1];
	const pin = frontmatter.match(/^sourceSha256:\s*([0-9a-f]{12})\s*$/m)?.[1];
	if (!source || !pin) {
		problems.push(`${rel}: missing translationOf or sourceSha256 in frontmatter`);
		continue;
	}
	if (!source.startsWith('docs/') || !source.endsWith('.md') || source.includes('..')) {
		problems.push(`${rel}: translationOf must be docs/<path>.md, got ${source}`);
		continue;
	}
	let body;
	try {
		body = await readFile(path.join(repo, source));
	} catch {
		problems.push(`${rel}: translationOf ${source} does not exist`);
		continue;
	}
	const current = createHash('sha256').update(body).digest('hex').slice(0, 12);
	if (current !== pin) {
		problems.push(
			`${rel}: ${source} changed since translation (pinned ${pin}, now ${current}); review the Korean page and set sourceSha256: ${current}`,
		);
	}
}

if (problems.length > 0) {
	for (const problem of problems) console.error(`check-ko: ${problem}`);
	process.exit(1);
}
console.log(`check-ko: ${pages.length} Korean pages match their English sources`);
