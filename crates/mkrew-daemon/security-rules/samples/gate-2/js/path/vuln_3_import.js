import express from 'express';
import { writeFile } from 'node:fs/promises';
import path from 'node:path';

const app = express();
app.use(express.json({ limit: '1mb' }));

const NOTES_DIR = path.resolve('data/notes');

app.put('/notes', async (req, res) => {
  const { title, content } = req.body;
  const target = path.resolve(NOTES_DIR, `${title}.md`);
  await writeFile(target, content, 'utf8');
  res.status(201).json({ saved: true });
});

export default app;
