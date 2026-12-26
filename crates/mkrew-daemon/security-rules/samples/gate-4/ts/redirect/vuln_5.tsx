import { redirect } from "next/navigation";
import { getSession } from "@/lib/session";

type Props = {
  searchParams: Promise<{ callback?: string }>;
};

export default async function ConsentPage({ searchParams }: Props) {
  const { callback } = await searchParams;
  const session = await getSession();

  if (session?.consented && callback) {
    redirect(callback);
  }

  return (
    <form action="/api/consent" method="post">
      <button type="submit">I agree</button>
    </form>
  );
}
