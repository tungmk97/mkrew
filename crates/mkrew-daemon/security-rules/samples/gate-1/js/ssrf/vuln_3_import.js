import express from 'express';

const app = express();
app.use(express.json());

async function deliver(subscription, event) {
  const response = await fetch(subscription.callbackUrl, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(event),
  });
  return response.status;
}

app.post('/webhooks/ping', async (req, res) => {
  const subscription = { callbackUrl: req.body.callbackUrl };
  const status = await deliver(subscription, { type: 'ping', sentAt: Date.now() });
  res.json({ delivered: status < 300, status });
});

export default app;
