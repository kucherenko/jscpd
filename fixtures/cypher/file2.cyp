// The same list for the club night
MATCH (climber:Person)-[ascent:CLIMBED]->(peak:Mountain)
WHERE peak.elevation > 4000 AND ascent.season = 'winter'
WITH climber, count(DISTINCT peak) AS summits, max(peak.elevation) AS highest
WHERE summits >= 3
OPTIONAL MATCH (climber)-[:MEMBER_OF]->(club:AlpineClub)
RETURN climber.name AS name, club.name AS club, summits, highest
ORDER BY summits DESC, highest DESC
LIMIT 25;
