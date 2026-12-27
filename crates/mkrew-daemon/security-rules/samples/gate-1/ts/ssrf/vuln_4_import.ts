import express, { Request, Response } from 'express';
import axios, { AxiosInstance } from 'axios';

class TenantClient {
  private readonly http: AxiosInstance;

  constructor(subdomain: string) {
    this.http = axios.create({ baseURL: `https://${subdomain}.crm.example.io/api` });
  }

  async contacts(): Promise<unknown> {
    const { data } = await this.http.get('/contacts');
    return data;
  }
}

const router = express.Router();

router.get('/contacts', async (req: Request, res: Response) => {
  const client = new TenantClient(String(req.headers['x-tenant'] ?? 'demo'));
  res.json(await client.contacts());
});

export default router;
