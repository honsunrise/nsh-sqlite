import { mount, Text } from "nsh";
import { roundTrip } from "sqlite-probe";

function check() {
  const rows = roundTrip(["草稿", "", "it's saved"]);
  if (rows.length !== 3 || rows[0] !== "草稿" || rows[1] !== "" || rows[2] !== "it's saved") {
    throw new Error("Unexpected SQLite result");
  }
  try {
    roundTrip(["duplicate", "duplicate"]);
    throw new Error("Expected a constraint error");
  } catch (error) {
    if (!String(error).includes("UNIQUE")) throw error;
  }
  if (roundTrip(["duplicate"])[0] !== "duplicate") throw new Error("Connection leaked across calls");
  return "SQLite passed";
}

mount(() => <Text>{check()}</Text>);
