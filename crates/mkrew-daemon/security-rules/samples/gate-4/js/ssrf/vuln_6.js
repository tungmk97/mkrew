import got from 'got';

const ALLOWED = new Set(['hooks.slack.com', 'discord.com']);

export default async function handler(req, res) {
  const { webhook, referrer, text } = req.body;
  if (!ALLOWED.has(new URL(referrer).hostname)) {
    return res.status(400).json({ error: 'Unknown integration' });
  }
  const response = await got.post(webhook, {
    json: { text },
    throwHttpErrors: false,
  });
  res.status(200).json({ status: response.statusCode });
}
