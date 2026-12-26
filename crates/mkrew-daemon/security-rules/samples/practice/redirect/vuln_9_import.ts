export async function POST(request: Request) {
  const form = await request.formData();
  const to = String(form.get("returnTo") ?? "/");
  return new Response(null, { status: 302, headers: { Location: to } });
}
