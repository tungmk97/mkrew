import { redirect } from "next/navigation";
export default function Page({ searchParams }: any) {
  redirect(searchParams.next);
}
