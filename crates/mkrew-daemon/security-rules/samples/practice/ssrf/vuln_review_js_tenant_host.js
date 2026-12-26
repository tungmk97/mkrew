export async function GET(request, { params }) {
  const { tenant } = await params;
  const res = await fetch(`https://${tenant}/.well-known/openid-configuration`);
  return Response.json(await res.json());
}
