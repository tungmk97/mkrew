const ALLOWED_HOSTS = new Set(['docs.acme.com', 'status.acme.com']);

export default function handler(req, res) {
  let destination;
  try {
    destination = new URL(req.query.to);
  } catch {
    return res.redirect(302, '/');
  }

  if (destination.protocol !== 'https:' || !ALLOWED_HOSTS.has(destination.hostname)) {
    return res.redirect(302, '/');
  }
  res.redirect(302, destination.href);
}
