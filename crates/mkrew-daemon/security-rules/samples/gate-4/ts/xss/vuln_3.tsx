type Props = {
  searchParams: Promise<{ notice?: string }>;
};

function stripScripts(value: string): string {
  return value.replace(/<script[\s\S]*?>[\s\S]*?<\/script>/gi, "");
}

export default async function LoginPage({ searchParams }: Props) {
  const { notice } = await searchParams;

  return (
    <main>
      {notice && <div dangerouslySetInnerHTML={{ __html: stripScripts(notice) }} />}
      <form action="/api/login" method="post">
        <input name="email" type="email" required />
        <button type="submit">Sign in</button>
      </form>
    </main>
  );
}
