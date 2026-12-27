import knex from '../../lib/knex';

export default async function handler(req, res) {
  const { city, minRating } = req.query;
  const listings = knex('listings').select('id', 'title', 'rating');

  if (typeof city === 'string') {
    listings.where('city', city);
  }
  if (minRating) {
    listings.where('rating', '>=', Number(minRating) || 0);
  }
  res.status(200).json(await listings.orderBy('rating', 'desc').limit(25));
}
