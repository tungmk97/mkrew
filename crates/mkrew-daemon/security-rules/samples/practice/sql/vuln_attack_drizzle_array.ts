import { createServerFn } from "@tanstack/react-start";
import { sql } from "drizzle-orm";
import { db } from "~/db";

export const search = createServerFn()
  .inputValidator((q: string) => q)
  .handler(async ({ data }) => {
    return db.execute(sql.raw(`select * from posts where title like '%${data}%'`));
  });
