// A project-owned synthetic child: the parent terminates it before startup commits.
import { ClientDatabase } from '../../../src/client/database.mjs';
const db = new ClientDatabase(process.argv[2], { deferStartup: true });
db.set('fixture_uncommitted', 'synthetic startup value');
process.stdout.write('fixture_startup_pending\n');
process.stdin.resume();
