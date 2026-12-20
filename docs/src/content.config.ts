import { defineCollection } from 'astro:content';
import { z } from 'astro/zod';
import { docsLoader, i18nLoader } from '@astrojs/starlight/loaders';
import { docsSchema, i18nSchema } from '@astrojs/starlight/schema';

export const collections = {
	i18n: defineCollection({ loader: i18nLoader(), schema: i18nSchema() }),
	docs: defineCollection({
		loader: docsLoader(),
		schema: docsSchema({
			extend: z.object({
				publishedAt: z.coerce.date().optional(),
				updatedAt: z.preprocess(
					(value) => value === null || value === '' ? undefined : value,
					z.coerce.date().optional(),
				),
				tags: z
					.array(z.string().trim().min(1))
					.refine((values) => new Set(values).size === values.length, {
						message: 'Tags must be unique within a page.',
					})
					.default([]),
			}),
		}),
	}),
};
