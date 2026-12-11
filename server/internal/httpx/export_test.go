package httpx

// Open reports how many slots key holds.
func (l *ConcurrencyLimiter) Open(key string) int {
	l.mu.Lock()
	defer l.mu.Unlock()
	return l.open[key]
}
