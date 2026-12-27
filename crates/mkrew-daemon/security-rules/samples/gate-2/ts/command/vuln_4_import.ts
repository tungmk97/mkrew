import type { NextApiRequest, NextApiResponse } from 'next';
import { execSync } from 'node:child_process';

interface PrintOptions {
  printer: string;
  copies: number;
}

function lpCommand({ printer, copies }: PrintOptions) {
  return `lp -d ${printer} -n ${copies} /var/spool/labels/latest.pdf`;
}

export default function handler(req: NextApiRequest, res: NextApiResponse) {
  if (req.method !== 'POST') {
    return res.status(405).end();
  }
  const options: PrintOptions = { printer: req.body.printer, copies: 1 };
  const jobId = execSync(lpCommand(options)).toString().trim();
  res.status(202).json({ jobId });
}
