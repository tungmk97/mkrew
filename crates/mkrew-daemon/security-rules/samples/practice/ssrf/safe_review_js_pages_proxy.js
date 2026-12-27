const baseURL = process.env.API_BASE_URL;

export default async function handler(req, res) {
  const { id } = req.query;
  const r = await fetch(baseURL + "/orders/" + id, { headers: { cookie: req.headers.cookie } });
  res.status(r.status).json(await r.json());
}
