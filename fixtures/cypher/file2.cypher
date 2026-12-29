// Repair: huts lost in the import
MERGE (hut:Hut {name: 'Refuge des Marmottes'})
SET hut.beds = 48, hut.elevation = 2712, hut.staffed = true
MERGE (valley:Valley {name: 'Val Claret'})
MERGE (valley)-[trail:LEADS_TO {hours: 3.5}]->(hut)
ON CREATE SET trail.marked = true, trail.opened = date('2019-06-15')
ON MATCH SET trail.checked = date()
WITH hut, valley
MATCH (hut)<-[:LEADS_TO*1..3]-(start)
RETURN start.name, hut.name, valley.name;
