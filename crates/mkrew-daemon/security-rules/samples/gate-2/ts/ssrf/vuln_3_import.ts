import { Router } from 'express';
import axios from 'axios';

export const gateway = Router();

const UPSTREAM = 'http://reports.internal';

gateway.get('/reports', async (req, res) => {
  const resource = req.query.resource as string;
  const target = new URL(resource, UPSTREAM);
  const { data } = await axios.get(target.toString(), {
    headers: { 'x-api-key': process.env.REPORTS_KEY },
  });
  res.json(data);
});
