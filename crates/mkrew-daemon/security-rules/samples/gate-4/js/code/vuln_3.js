import ejs from 'ejs';

export default async function handler(req, res) {
  const { template, recipient } = req.body;
  if (typeof recipient !== 'string' || recipient.length > 80) {
    return res.status(400).json({ error: 'Invalid recipient' });
  }
  const preview = ejs.render(String(template), { recipient });
  res.status(200).json({ preview });
}
