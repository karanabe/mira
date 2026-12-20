// @ts-check
import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import sitemap from './src/plugins/sitemap.mjs';

const project = {
	title: 'Mira',
	description: 'Read local Markdown in your terminal or browser with Mira.',
	site: 'https://mira.foundation2.dev',
	repository: 'https://github.com/karanabe/mira',
};

const locales = {
	root: { label: 'English', lang: 'en' },
	ja: { label: '日本語', lang: 'ja' },
};

export default defineConfig({
	site: project.site,
	integrations: [
		sitemap(locales),
		starlight({
			title: project.title,
			logo: { src: './public/favicon.svg' },
			description: project.description,
			locales,
			social: [{ icon: 'github', label: 'GitHub', href: project.repository }],
			editLink: {
				baseUrl: `${project.repository}/edit/master/docs/`,
			},
			customCss: [
				'./src/styles/theme.css',
				'./src/styles/site.css',
			],
			components: {
				Head: './src/components/MetadataHead.astro',
				Header: './src/components/SiteHeader.astro',
				SiteTitle: './src/components/SiteNavigation.astro',
				Sidebar: './src/components/SiteSidebar.astro',
				PageTitle: './src/components/PageTitle.astro',
			},
			expressiveCode: {
				// Slack Ochin is the light theme; Tokyo Night is the dark theme.
				themes: ['slack-ochin', 'tokyo-night'],
				useStarlightUiThemeColors: true,
				styleOverrides: { borderRadius: '0.75rem' },
			},
			lastUpdated: false,
			tableOfContents: { minHeadingLevel: 2, maxHeadingLevel: 4 },
			sidebar: [
				{
					label: 'Guides',
					translations: { ja: 'ガイド' },
					items: [{ autogenerate: { directory: 'guides' } }],
				},
				{
					label: 'Reference',
					translations: { ja: 'リファレンス' },
					items: [{ autogenerate: { directory: 'reference' } }],
				},
			],
		}),
	],
});
