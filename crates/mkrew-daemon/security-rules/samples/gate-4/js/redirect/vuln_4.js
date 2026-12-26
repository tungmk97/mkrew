const TRUSTED = 'https://app.example.com';

export default function handler(req, res) {
  const destination = String(req.query.url || TRUSTED);
  if (!destination.startsWith(TRUSTED)) {
    return res.status(400).json({ error: 'Untrusted destination' });
  }
  res.setHeader('Cache-Control', 'no-store');
  res.redirect(302, destination);
}
