"use server";
import { redirect } from "next/navigation";

export const finish = async (returnTo: string) => {
  redirect(returnTo);
};
