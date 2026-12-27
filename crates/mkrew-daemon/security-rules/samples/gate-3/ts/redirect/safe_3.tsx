import { redirect } from "next/navigation";

const ACCOUNTS_ORIGIN = "https://accounts.example.com";

export default async function ContinuePage({ searchParams }: { searchParams: Promise<{ url?: string }> }) {
  const { url } = await searchParams;
  if (url && URL.canParse(url)) {
    const target = new URL(url);
    if (target.origin === ACCOUNTS_ORIGIN) {
      redirect(target.href);
    }
  }

  return <p>Nothing to continue to.</p>;
}
