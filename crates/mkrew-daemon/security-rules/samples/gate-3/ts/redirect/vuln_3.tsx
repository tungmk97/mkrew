import { redirect } from "next/navigation";

type Props = {
  searchParams: Promise<{ url?: string }>;
};

const ACCOUNTS = "https://accounts.example.com";

export default async function ContinuePage({ searchParams }: Props) {
  const { url } = await searchParams;
  if (url && url.startsWith(ACCOUNTS)) {
    redirect(url);
  }

  return <p>Nothing to continue to.</p>;
}
