import { Controller, Get, Query } from "@nestjs/common";
import { InjectDataSource } from "@nestjs/typeorm";
import { DataSource } from "typeorm";

@Controller("audit")
export class AuditController {
  constructor(@InjectDataSource() private readonly dataSource: DataSource) {}

  @Get()
  list(@Query("actor") actor: string) {
    return this.dataSource
      .createQueryBuilder()
      .select("log.*")
      .from("audit_log", "log")
      .where("log.actor = :actor", { actor: String(actor) })
      .orderBy("log.created_at", "DESC")
      .limit(20)
      .getRawMany();
  }
}
