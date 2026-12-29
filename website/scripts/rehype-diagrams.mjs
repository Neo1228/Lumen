// Mermaid fences become two inline SVGs (light and dark) at build time.
// custom.css shows the one that matches Starlight's `data-theme`; no script runs.
// Each diagram scales to the column; the "Full size" checkbox shows natural size with scrolling.
// The build needs Chromium: `npx playwright install chromium`.
// Sources, read 2026-12-29:
// - https://github.com/mermaid-js/mermaid/releases/tag/mermaid%4012.0.0 (ELK default, redux themes)
// - https://github.com/remcohaszing/mermaid-isomorphic/issues/15 (no ELK with Mermaid 11)
// - https://github.com/remcohaszing/rehype-mermaid (`inline-svg` has no dark option)
// - https://github.com/Wave-RF/astro-themed-mermaid (`<br></br>` in Chromium's HTML parser)
// - https://docs.astro.build/en/reference/markdown-processors/unified/ (rehype plugins)
import { fromHtmlIsomorphic } from 'hast-util-from-html-isomorphic';
import { createMermaidRenderer } from 'mermaid-isomorphic';

const themes = { light: 'redux-color', dark: 'redux-dark-color' };
const render = createMermaidRenderer();

const element = (tagName, properties, children = []) => ({ type: 'element', tagName, properties, children });
const text = (node) => node.value ?? node.children?.map(text).join('') ?? '';

/** Every `<pre><code class="language-mermaid">` with its place in the tree. */
function findBlocks(node, found = []) {
	node.children?.forEach((child, index) => {
		const code = child.tagName === 'pre' ? child.children.find((c) => c.tagName === 'code') : undefined;
		if (code?.properties.className?.includes('language-mermaid')) {
			found.push({ parent: node, index, source: text(code) });
		} else findBlocks(child, found);
	});
	return found;
}

export default function rehypeDiagrams() {
	return async (tree, file) => {
		const blocks = findBlocks(tree);
		if (blocks.length === 0) return;
		const sources = blocks.map((block) => block.source);
		const rendered = await Promise.all(
			Object.entries(themes).map(async ([mode, theme]) => {
				const results = await render(sources, {
					prefix: `mermaid-${mode}`,
					mermaidConfig: {
						theme,
						fontFamily: 'arial, sans-serif',
						// Narrow, wrapped sequence diagrams stay legible when scaled to the column.
						sequence: { wrap: true, width: 130, actorMargin: 12, diagramMarginX: 8 },
					},
				});
				return results.map((result) => {
					if (result.status === 'rejected') file.fail(`Mermaid: ${result.reason}`);
					const svg = result.value.svg.replaceAll('<br></br>', '<br>');
					const [node] = fromHtmlIsomorphic(svg, { fragment: true }).children;
					return { width: result.value.width, node: element('div', { className: [`diagram-${mode}`] }, [node]) };
				});
			}),
		);
		blocks.forEach(({ parent, index }, i) => {
			const toggle = element('label', { className: ['diagram-toggle'] }, [
				element('input', { type: 'checkbox' }),
				{ type: 'text', value: ' Full size' },
			]);
			const canvas = element(
				'div',
				{ className: ['diagram-canvas'], tabIndex: 0 },
				rendered.map((mode) => mode[i].node),
			);
			parent.children[index] = element(
				'div',
				{ className: ['diagram', 'not-content'], style: `--diagram-width: ${Math.ceil(rendered[0][i].width)}px` },
				[toggle, canvas],
			);
		});
	};
}
