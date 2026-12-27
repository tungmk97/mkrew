import express from 'express';

const app = express();
app.use(express.text({ type: 'application/json' }));

function parsePreferences(raw) {
  try {
    return JSON.parse(raw);
  } catch {
    return null;
  }
}

app.put('/preferences', (req, res) => {
  const preferences = parsePreferences(req.body);
  if (!preferences || typeof preferences !== 'object') {
    return res.status(400).json({ error: 'body must be a JSON object' });
  }
  res.json({ theme: preferences.theme === 'dark' ? 'dark' : 'light' });
});

export default app;
