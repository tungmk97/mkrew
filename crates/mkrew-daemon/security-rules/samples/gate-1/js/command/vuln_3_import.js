import express from 'express';
import { execSync } from 'node:child_process';

const app = express();
app.use(express.json());

class Archiver {
  constructor(outputDir) {
    this.outputDir = outputDir;
  }

  bundle(label) {
    const target = `${this.outputDir}/${Date.now()}.tar.gz`;
    execSync(`tar -czf ${target} --label="${label}" ./reports`);
    return target;
  }
}

const archiver = new Archiver('/var/backups');

app.post('/backups', (req, res) => {
  const { label = 'nightly' } = req.body;
  const file = archiver.bundle(label);
  res.status(201).json({ file });
});

export default app;
