import express from 'express';

const app = express();
app.use(express.json());

const INTEGRATIONS = new Map([
  ['slack', 'https://status.slack.com/api/v2.0.0/current'],
  ['github', 'https://api.github.com/zen'],
  ['stripe', 'https://api.stripe.com/healthcheck'],
]);

app.post('/integrations/verify', async (req, res) => {
  const url = INTEGRATIONS.get(req.body.provider);
  if (!url) {
    return res.status(400).json({ error: 'unknown provider' });
  }
  const response = await fetch(url, { redirect: 'error' });
  res.json({ reachable: response.ok });
});

export default app;
