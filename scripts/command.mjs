// Sends one command to a running development version of Stock View on this computer:
//   npm run -s command                                    lists the commands
//   npm run -s command -- open_stock '{"symbol":"AVGO"}'  runs one
import { createConnection } from 'node:net';
import { join } from 'node:path';

const [command = 'list_commands', args = '{}'] = process.argv.slice(2);

function fail(message) {
  console.error(message);
  process.exit(1);
}

const folder = process.env.XDG_RUNTIME_DIR ?? fail('XDG_RUNTIME_DIR is not set, so the app cannot be found.');
let request;
try {
  request = JSON.stringify({ command, arguments: JSON.parse(args) });
} catch {
  fail(`The arguments must be JSON, such as '{"symbol":"AVGO"}'.`);
}

const socket = createConnection(join(folder, 'stock-view-dev.sock'));
let answer = '';
socket.setEncoding('utf8');
socket.on('connect', () => socket.write(`${request}\n`));
socket.on('error', () => fail('Stock View is not running. Start it with npm run dev.'));
socket.on('data', (part) => {
  answer += part;
  if (!answer.endsWith('\n')) return;
  socket.end();
  const { result, error } = JSON.parse(answer);
  if (error) fail(error);
  if (command === 'list_commands') {
    for (const { name, description, parameters } of result) {
      console.log(`${name}\n  ${description}`);
      for (const [key, p] of Object.entries(parameters.properties)) {
        const optional = parameters.required.includes(key) ? '' : ' (optional)';
        console.log(`  - ${key}${optional}: ${p.description}${p.enum ? `. One of ${p.enum.join(', ')}` : ''}`);
      }
    }
  } else {
    console.log(JSON.stringify(result, null, 2));
  }
});
