import DOMPurify from "isomorphic-dompurify";

type Props = {
  searchParams: Promise<{ notice?: string }>;
};

export default async function LoginPage({ searchParams }: Props) {
  const { notice = "" } = await searchParams;
  const clean = DOMPurify.sanitize(notice, { ALLOWED_TAGS: ["b", "i", "em", "strong"] });

  return (
    <main>
      {clean && <div dangerouslySetInnerHTML={{ __html: clean }} />}
      <form action="/api/login" method="post">
        <input name="email" type="email" required />
        <button type="submit">Sign in</button>
      </form>
    </main>
  );
}
