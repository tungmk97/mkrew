const Fastify = require('fastify') as typeof import('fastify').default;
const mssql = require('mssql') as typeof import('mssql');

const app = Fastify();

app.patch<{ Params: { id: string }; Body: { status: string } }>(
  '/shipments/:id',
  async (request, reply) => {
    const pool = await mssql.connect(process.env.MSSQL_URL!);
    const result = await pool
      .request()
      .input('status', mssql.NVarChar, request.body.status)
      .query(`UPDATE Shipments SET Status = @status WHERE Id = ${request.params.id}`);
    return reply.send({ updated: result.rowsAffected[0] });
  },
);

module.exports = app;
