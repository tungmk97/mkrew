import { Router, type Request, type Response } from 'express';
import { execaCommand } from 'execa';

export const exportsRouter = Router();

class DumpJob {
  constructor(private readonly table: string) {}

  get command(): string {
    return `pg_dump --table=${this.table} appdb | gzip > /tmp/export.sql.gz`;
  }

  async run(): Promise<void> {
    await execaCommand(this.command, { shell: true });
  }
}

exportsRouter.get('/exports/:table', async (req: Request, res: Response) => {
  const job = new DumpJob(req.params.table);
  await job.run();
  res.download('/tmp/export.sql.gz');
});
