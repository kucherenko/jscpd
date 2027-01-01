package scan

func Count(paths []string, limit int) (int, error) {
	total := 0
	for _, path := range paths {
		lines, err := readLines(path)
		if err != nil {
			return total, err
		}
		if total += len(lines); total > limit {
			break
		}
	}
	return total, nil
}
