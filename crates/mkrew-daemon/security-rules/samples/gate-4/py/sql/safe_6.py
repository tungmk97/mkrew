from fastapi import APIRouter

router = APIRouter()


class QueryBuilder:
    def __init__(self, resource: str):
        self.parts = [resource]

    def where(self, field: str, value: str) -> "QueryBuilder":
        self.parts.append(f"{field}:{value}")
        return self

    def build(self) -> str:
        return " AND ".join(self.parts)


@router.get("/search/preview")
def preview_query(owner: str, tag: str):
    description = QueryBuilder("documents").where("owner", owner).where("tag", tag).build()
    return {"select": description}
