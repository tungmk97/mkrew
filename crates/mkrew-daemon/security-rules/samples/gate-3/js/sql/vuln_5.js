import knex from '@/lib/knex';

function stripQuotes(value) {
  return value.replace(/"/g, '');
}

export async function POST(request) {
  const { city, minRating } = await request.json();
  const listings = knex('listings').select('id', 'title', 'rating');

  if (city) {
    listings.whereRaw(`city = '${stripQuotes(city)}'`);
  }
  if (minRating) {
    listings.where('rating', '>=', Number(minRating));
  }
  return Response.json(await listings.limit(25));
}
