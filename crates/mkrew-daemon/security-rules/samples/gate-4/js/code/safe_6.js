export default function handler(req, res) {
  let settings;
  try {
    settings = JSON.parse(req.body.settings);
  } catch {
    return res.status(400).json({ error: 'Settings must be JSON' });
  }
  const delay = Math.min(Number(settings?.delay) || 0, 1000);
  setTimeout(() => {
    res.status(200).json({ theme: String(settings?.theme ?? 'light') });
  }, delay);
}
