const COMPANY_DOMAIN = 'acme.com';

export default function handler(req, res) {
  let destination;
  try {
    destination = new URL(req.query.to);
  } catch {
    return res.redirect(302, '/');
  }

  if (!destination.hostname.endsWith(COMPANY_DOMAIN)) {
    return res.redirect(302, '/');
  }
  res.redirect(302, destination.href);
}
