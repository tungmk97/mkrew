from fastapi import FastAPI
from fastapi.responses import JSONResponse

app = FastAPI()


class QueryBuilder:
    def __init__(self, index: str):
        self.body = {"index": index, "filters": []}

    def where(self, field: str, value: str) -> "QueryBuilder":
        self.body["filters"].append({"term": {field: value}})
        return self


@app.get("/search/preview")
def preview(author: str, tag: str):
    query = QueryBuilder("posts").where("author", author).where("tag", tag)
    description = f"select posts by {author} tagged {tag}"
    return JSONResponse({"query": query.body, "description": description})
