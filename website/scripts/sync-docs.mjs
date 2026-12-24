// Generate the Starlight pages from ../docs, the single source of the documentation.
// Output (src/content/docs/docs/) is ignored by git and rebuilt on every build.
import { mkdir, readdir, readFile, rm, stat, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const site = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const repo = path.resolve(site, '..');
const source = path.join(repo, 'docs');
const output = path.join(site, 'src/content/docs/docs');
const github = 'https://github.com/Neo1228/Lumen';
const posix = (file) => file.split(path.sep).join('/');

/** `docs/guide/files.md` -> `docs/guide/files`; a README is its folder's index. */
const route = (rel) => posix(path.join('docs', rel)).replace(/(\/README)?\.md$/, '');

const files = (await readdir(source, { recursive: true }))
	.map(posix)
	.filter((rel) => rel.endsWith('.md'))
	.sort();
const pages = new Set(files);

// docs/README.md decides the sidebar labels and order.
const index = new Map();
const readme = await readFile(path.join(source, 'README.md'), 'utf8');
for (const [, label, target] of readme.matchAll(/\[([^\]]+)\]\(([^)#\s]+\.md)\)/g)) {
	if (pages.has(target) && !index.has(target)) {
		index.set(target, { label: label.replaceAll('`', ''), order: index.size + 1 });
	}
}

async function rewrite(target, rel, outFile) {
	if (/^([a-z][a-z0-9+.-]*:|#)/i.test(target)) return target;
	const [file, ...rest] = target.split('#');
	const anchor = rest.length ? `#${rest.join('#')}` : '';
	const absolute = path.resolve(source, path.dirname(rel), decodeURIComponent(file));
	const info = await stat(absolute).catch(() => null);
	if (!info) throw new Error(`docs/${rel}: broken link ${target}`);
	const inDocs = posix(path.relative(source, absolute));
	const page = info.isDirectory() ? posix(path.join(inDocs, 'README.md')) : inDocs;
	if (pages.has(page)) {
		const relative = path.posix.relative(route(rel), route(page));
		return `${relative ? `${relative}/` : './'}${anchor}`;
	}
	// Images stay where they are; Astro optimises them from the generated page.
	if (/\.(png|jpe?g|gif|webp|svg)$/i.test(file)) {
		return posix(path.relative(path.dirname(outFile), absolute)) + anchor;
	}
	const inRepo = posix(path.relative(repo, absolute));
	return `${github}/${info.isDirectory() ? 'tree' : 'blob'}/main/${inRepo}${anchor}`;
}

/** Rewrite link targets outside fenced blocks and code spans. */
async function rewriteLinks(markdown, rel, outFile) {
	const lines = markdown.split('\n');
	let fence = null;
	for (let i = 0; i < lines.length; i += 1) {
		const mark = lines[i].match(/^\s*(```+|~~~+)/)?.[1];
		if (fence) {
			if (mark?.startsWith(fence)) fence = null;
			continue;
		}
		if (mark) {
			fence = mark;
			continue;
		}
		const parts = lines[i].split(/(`[^`]*`)/);
		for (let p = 0; p < parts.length; p += 2) {
			const matches = [...parts[p].matchAll(/(\]\(\s*<?|^\s*\[[^\]]+\]:\s*<?)([^)\s>]+)/g)];
			for (const match of matches.reverse()) {
				const start = match.index + match[1].length;
				const next = await rewrite(match[2], rel, outFile);
				parts[p] = parts[p].slice(0, start) + next + parts[p].slice(start + match[2].length);
			}
		}
		lines[i] = parts.join('');
	}
	return lines.join('\n');
}

await rm(output, { recursive: true, force: true });
for (const rel of files) {
	const outFile = path.join(output, rel.replace(/(^|\/)README\.md$/, '$1index.md'));
	let body = await readFile(path.join(source, rel), 'utf8');
	const entry = index.get(rel);
	const heading = body.match(/^# (.+)\r?\n/);
	const title = heading?.[1].replaceAll('`', '').trim() ?? entry?.label;
	if (!title) throw new Error(`docs/${rel}: no H1 and no entry in docs/README.md`);
	if (heading) body = body.slice(heading[0].length);
	const label = rel.endsWith('README.md') ? 'Overview' : entry?.label;
	const front = [
		'---',
		`title: ${JSON.stringify(title)}`,
		`editUrl: ${JSON.stringify(`${github}/edit/main/docs/${rel}`)}`,
		'sidebar:',
		`  order: ${rel.endsWith('README.md') ? 0 : (entry?.order ?? 999)}`,
		...(label ? [`  label: ${JSON.stringify(label)}`] : []),
		'---',
		'',
	].join('\n');
	await mkdir(path.dirname(outFile), { recursive: true });
	await writeFile(outFile, front + (await rewriteLinks(body, rel, outFile)));
}

await mkdir(path.join(site, 'public'), { recursive: true });
const mark = await readFile(path.join(repo, 'assets/lumen-mark.svg'), 'utf8');
// The mark is dark grey; lighten it for dark browser tab bars.
const adaptive = mark.replace(
	'</title>',
	'</title><style>@media (prefers-color-scheme: dark) { path { fill: #e6e6e6; } }</style>',
);
await writeFile(path.join(site, 'public/favicon.svg'), adaptive);
console.log(`sync-docs: ${files.length} pages from docs/`);
