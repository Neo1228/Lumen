// @ts-check
import { unified } from '@astrojs/markdown-remark';
import starlight from '@astrojs/starlight';
import { defineConfig } from 'astro/config';
import rehypeDiagrams from './scripts/rehype-diagrams.mjs';

const group = (label, ko, directory, collapsed = false) => ({
	label,
	translations: { ko },
	collapsed,
	items: [{ autogenerate: { directory } }],
});

export default defineConfig({
	markdown: {
		// Diagram sources and reasons: scripts/rehype-diagrams.mjs
		processor: unified({ rehypePlugins: [rehypeDiagrams] }),
	},
	site: 'https://neo1228.github.io',
	base: '/Lumen',
	trailingSlash: 'always',
	devToolbar: { enabled: false },
	integrations: [
		starlight({
			title: 'Lumen',
			description: 'A native GPU coding-agent workspace written in Rust.',
			logo: {
				light: '../assets/lumen-mark.svg',
				dark: '../assets/lumen-mark-dark.svg',
			},
			favicon: '/favicon.svg',
			social: [{ icon: 'github', label: 'GitHub', href: 'https://github.com/Neo1228/Lumen' }],
			defaultLocale: 'root',
			locales: {
				root: { label: 'English', lang: 'en' },
				ko: { label: '한국어', lang: 'ko' },
			},
			customCss: ['./src/styles/custom.css'],
			// Shiki has no Caddyfile grammar; nginx is the closest.
			expressiveCode: { shiki: { langAlias: { caddyfile: 'nginx' } } },
			sidebar: [
				{ label: 'Documentation', translations: { ko: '문서 개요' }, slug: 'docs' },
				group('Getting started', '시작하기', 'docs/getting-started'),
				group('User guide', '사용 가이드', 'docs/guide'),
				{
					label: 'Reference',
					translations: { ko: '레퍼런스' },
					collapsed: true,
					items: [
						{ autogenerate: { directory: 'docs/reference' } },
						'docs/schemas/plugins/host-api-methods',
					],
				},
				group('Architecture', '아키텍처', 'docs/architecture', true),
				group('Development', '개발', 'docs/development', true),
			],
		}),
	],
});
