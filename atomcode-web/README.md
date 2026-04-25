# AtomCode Web Interface

A web-based interface for AtomCode that allows you to view conversation history and continue chatting in your browser.

## Features

- **Session Management**: View, search, and create new sessions
- **Real-time Chat**: Streaming responses from the AtomCode daemon
- **Markdown Support**: Markdown rendering with syntax highlighting
- **Tool Call Display**: Show AI tool calls and results
- **Daemon Status Monitoring**: Real-time status of the AtomCode daemon
- **Beautiful UI**: Modern, responsive interface with dark theme

## Tech Stack

- **Frontend**: React 18 + TypeScript
- **Styling**: Tailwind CSS
- **API Communication**: Axios + SSE (Server-Sent Events)
- **Markdown**: React Markdown
- **Code Highlighting**: React Syntax Highlighter
- **Build Tool**: Vite

## Prerequisites

Before running the web interface, you need to have:

1. **AtomCode Daemon**: The AtomCode daemon must be running
2. **Node.js**: Version 18 or higher
3. **npm**: or yarn**: Package manager

## Installation

1. **Clone the repository and navigate to the web directory:

```bash
cd atomcode-web
```

2. **Install dependencies**:

```bash
npm install
```

## Running the Application

### Development Mode

1. **Start the AtomCode Daemon**:

First, make sure the AtomCode daemon is running:

```bash
# From the root of the AtomCode repository
cargo run -p atomcode-daemon
```

2. **Start the web development server**:

```bash
npm run dev
```

3. **Open your browser** and navigate to `http://localhost:5173`

### Production Mode

1. **Build the application**:

```bash
npm run build
```

2. **Preview the production build**:

```bash
npm run preview
```

## Configuration

The web interface connects to the AtomCode daemon at `http://localhost:13456` by default. If you need to change this, you can modify the `API_BASE_URL` in `src/services/api.ts`.

## Project Structure

```
atomcode-web/
├── src/
│   ├── components/
│   │   ├── ChatInterface.tsx    # Main chat interface
│   │   └── SessionList.tsx      # Session list sidebar
│   ├── services/
│   │   └── api.ts            # API service layer
│   ├── types/
│   │   └── api.ts            # TypeScript type definitions
│   ├── App.tsx              # Main application component
│   ├── main.tsx            # Application entry point
│   └── index.css            # Global styles
├── public/                    # Static assets
├── index.html                # HTML template
├── package.json              # Dependencies and scripts
├── tailwind.config.js        # Tailwind CSS configuration
├── postcss.config.js       # PostCSS configuration
└── vite.config.ts         # Vite configuration
```

## Usage

1. **Select a Session**: Choose a session from the sidebar or create a new one
2. **Start Chatting**: Type your message in the input field and press Enter
3. **View History**: Scroll through the conversation history
4. **Monitor Daemon**: Check the daemon status indicator in the top right corner

## Development

### Linting

```bash
npm run lint
```

### Type Checking

```bash
npx tsc
```

## License

MIT License. See the main AtomCode LICENSE for details.

## Contributing

Contributions are welcome! Please feel free to submit a Pull Request.