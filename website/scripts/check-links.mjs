// Fail the build on a broken internal link, asset or anchor in dist/, and on a
// link to a repository file that does not exist.
import { readdir, readFile, stat } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const site = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const repo = path.resolve(site, '..');
const dist = path.join(site, 'dist');
const origin = 'https://neo1228.github.io';
const base = '/Lumen/';
const blob = /^https:\/\/github\.com\/Neo1228\/Lumen\/(?:blob|tree|edit)\/main\/([^#?]+)/;

const exists = (file) => stat(file).then((info) => info.isFile(), () => false);
const decode = (text) =>
	text.replaceAll('&amp;', '&').replaceAll('&#38;', '&').replaceAll('&#x26;', '&');

const html = (await readdir(dist, { recursive: true })).filter((file) => file.endsWith('.html'));
const documents = new Map();
for (const file of html) {
	const text = await readFile(path.join(dist, file), 'utf8');
	const ids = new Set([...text.matchAll(/\sid="([^"]*)"/g)].map((match) => decode(match[1])));
	// Markup shown as code is not a link.
	const markup = text.replace(/<(pre|code|script|style)\b[\s\S]*?<\/\1>/g, '');
	const links = [];
	for (const [, attribute, value] of markup.matchAll(/\s(href|src|srcset)="([^"]*)"/g)) {
		const values =
			attribute === 'srcset' ? value.split(',').map((part) => part.trim().split(/\s+/)[0]) : [value];
		links.push(...values.map(decode));
	}
	documents.set(file.split(path.sep).join('/'), { ids, links });
}

const broken = [];
let checked = 0;
for (const [file, { links }] of documents) {
	const page = new URL(base + file.replace(/index\.html$/, ''), origin);
	for (const link of links) {
		const source = link.match(blob)?.[1];
		if (source) {
			checked += 1;
			if (!(await stat(path.join(repo, decodeURIComponent(source))).catch(() => null))) {
				broken.push(`${file}: ${link} (no such file in the repository)`);
			}
			continue;
		}
		const url = new URL(link, page);
		if (url.origin !== origin) continue;
		// The error page names a canonical /404/ URL that no host serves.
		if (file === '404.html' && url.pathname.endsWith('/404/')) continue;
		checked += 1;
		if (!url.pathname.startsWith(base)) {
			broken.push(`${file}: ${link} (outside ${base})`);
			continue;
		}
		let target = decodeURIComponent(url.pathname.slice(base.length));
		if (target === '' || target.endsWith('/')) target += 'index.html';
		if (!(await exists(path.join(dist, target)))) {
			if (!(await exists(path.join(dist, target, 'index.html')))) {
				broken.push(`${file}: ${link} (missing ${target})`);
				continue;
			}
			target += '/index.html';
		}
		const anchor = decodeURIComponent(url.hash.slice(1));
		if (anchor && documents.has(target) && !documents.get(target).ids.has(anchor)) {
			broken.push(`${file}: ${link} (no anchor #${anchor})`);
		}
	}
}

if (broken.length) {
	console.error(`check-links: ${broken.length} broken link(s)\n${broken.join('\n')}`);
	process.exit(1);
}
console.log(`check-links: ok (${documents.size} pages, ${checked} links)`);
