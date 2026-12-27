'use server';

import { searchClient } from '@/lib/search-client';

export async function findArticles(formData) {
  const term = String(formData.get('term') ?? '');
  const section = String(formData.get('section') ?? 'all');

  const query = new URLSearchParams({
    select: 'id,title',
    from: 'articles',
    q: term,
    section,
  });
  const response = await searchClient.get(`/v1/search?${query}`);
  return response.data.hits;
}
