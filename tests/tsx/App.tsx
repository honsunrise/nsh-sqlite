import { mount, Text, View } from "nsh";
import { backendInfo, Database } from "nsh-sqlite";

function exercise() {
  const first = Database.open(":memory:");
  const second = new Database(":memory:");
  try {
    const schema = "CREATE TABLE notes(id INTEGER PRIMARY KEY, title TEXT UNIQUE)";
    first.exec(schema);
    second.exec(schema);
    const insert = "INSERT INTO notes(title) VALUES (?)";
    const added = first.execute(insert, ["草稿"]);
    const row = first.queryOne("SELECT title FROM notes WHERE id = ?", [added.lastInsertRowId]);
    let constraint = false;
    try {
      first.batch([{ sql: insert, params: ["pending"] }, { sql: insert, params: ["草稿"] }]);
    } catch (error) {
      if (!String(error).includes("UNIQUE")) throw error;
      constraint = true;
    }
    const remaining = first.query("SELECT title FROM notes ORDER BY id");
    const isolated = second.query("SELECT title FROM notes").length === 0;
    first.close();
    first.close();
    let closed = false;
    try {
      first.exec("SELECT 1");
    } catch (error) {
      if ((error as { code?: string }).code !== "ERR_SQLITE_CLOSED") throw error;
      closed = !first.isOpen;
    }
    const other = second.execute(insert, ["saved"]);
    const independent = isolated && second.isOpen;
    return (
      <View>
        <Text>{`Backend ${backendInfo().engine}`}</Text>
        <Text>{`Inserted ${added.changes}: ${row?.title}`}</Text>
        <Text>{`Rollback ${constraint}: ${remaining.length} ${remaining[0]?.title}`}</Text>
        <Text>{`Closed ${closed}`}</Text>
        <Text>{`Isolated ${independent}: ${other.changes}`}</Text>
      </View>
    );
  } finally {
    first.close();
    second.close();
  }
}

mount(exercise);
