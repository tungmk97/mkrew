class QueryString {
  constructor() {
    this.parts = [];
  }

  where(key, value) {
    this.parts.push(`${key}=${encodeURIComponent(value)}`);
    return this;
  }

  toString() {
    return this.parts.join('&');
  }
}

export default async function handler(req, res) {
  const query = new QueryString().where('select', 'id,total').where('customer', req.query.customer ?? '');
  const response = await fetch(`https://search.example.com/v1/orders?${query}`);
  res.status(response.status).json(await response.json());
}
