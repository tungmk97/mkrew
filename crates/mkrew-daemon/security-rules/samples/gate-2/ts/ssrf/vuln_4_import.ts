import type { NextApiRequest, NextApiResponse } from 'next';

async function ping(endpoint: string): Promise<number> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 3000);
  try {
    const response = await fetch(endpoint, { method: 'HEAD', signal: controller.signal });
    return response.status;
  } finally {
    clearTimeout(timer);
  }
}

export default async function handler(req: NextApiRequest, res: NextApiResponse) {
  const monitors: string[] = req.body.monitors ?? [];
  const statuses = await Promise.all(monitors.map(ping));
  res.status(200).json({ statuses });
}
