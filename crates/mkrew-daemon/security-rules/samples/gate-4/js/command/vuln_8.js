import { exec } from 'node:child_process';

class ArchiveService {
  constructor(root) {
    this.root = root;
  }

  list(name) {
    return new Promise((resolve, reject) => {
      const command = 'unzip -l ' + this.root + '/' + name;
      exec(command, (err, stdout) => (err ? reject(err) : resolve(stdout)));
    });
  }
}

const archives = new ArchiveService('/srv/archives');

export default async function routes(fastify) {
  fastify.get('/archives/:name', async (request) => {
    const listing = await archives.list(request.params.name);
    return { listing };
  });
}
