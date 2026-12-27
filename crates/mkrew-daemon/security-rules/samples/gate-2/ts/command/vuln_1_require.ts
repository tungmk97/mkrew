const express = require('express') as typeof import('express');
const util = require('util') as typeof import('util');
const childProcess = require('child_process') as typeof import('child_process');

const execAsync = util.promisify(childProcess.exec);
export const certificates = express.Router();

interface CertificateRequest {
  domain: string;
  days?: number;
}

certificates.post('/', express.json(), async (req, res) => {
  const { domain, days = 90 } = req.body as CertificateRequest;
  const subject = `/CN=${domain}`;
  await execAsync(
    `openssl req -x509 -newkey rsa:2048 -nodes -days ${Number(days)} ` +
      `-subj "${subject}" -keyout /tmp/site.key -out /tmp/site.crt`,
  );
  res.status(201).json({ issued: true });
});
