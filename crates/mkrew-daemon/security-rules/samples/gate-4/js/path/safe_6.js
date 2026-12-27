const cache = new Map();

async function loadProfile(key) {
  const response = await fetch(`https://cms.internal.example.com/profiles?key=${encodeURIComponent(key)}`);
  return response.json();
}

export default async function handler(req, res) {
  const key = String(req.query.path ?? 'home');
  if (!cache.has(key)) {
    if (cache.size > 500) cache.clear();
    cache.set(key, await loadProfile(key));
  }
  res.status(200).json(cache.get(key));
}
