package client

import "videron/internal/pythonrun"

// StartPythonScript is a desktop editor action. It is not part of the
// extension or agent protocol. Note loading and synchronization never run code.
func (a *App) StartPythonScript(id, source string) error {
	a.mu.Lock()
	ctx := a.ctx
	if ctx == nil || !a.canUnlockNote() {
		a.mu.Unlock()
		return errLocked
	}
	run, err := a.python.Reserve(ctx, id)
	a.mu.Unlock()
	if err != nil {
		return err
	}
	return run.Start(source, func(e pythonrun.Event) {
		a.emit(ctx, "videron:python-terminal", e)
	})
}

func (a *App) WritePythonInput(id, line string) error {
	return a.python.Input(id, line)
}

func (a *App) StopPythonScript(id string) {
	a.python.Stop(id)
}
