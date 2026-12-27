const MESSAGES = {
  expired: 'Your session has expired.',
  denied: 'Access was denied.',
};

export default function handler(req, res) {
  const code = String(req.query.error);
  const message = Object.hasOwn(MESSAGES, code) ? MESSAGES[code] : 'Something went wrong.';

  res.setHeader('Content-Type', 'text/html');
  res.status(400).send(`<p class="error">${message}</p><a href="/login">Back to sign in</a>`);
}
